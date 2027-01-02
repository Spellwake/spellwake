import { useEffect, useState } from "react";
import { ActionButton, TextField } from "@spellwake/ui";
import { Check, LoaderCircle } from "@spellwake/ui/icons";
import {
  PLAYER_PROMPT_NAME_BYTES,
  type PlayerChoicePage,
  type PlayerDecision,
} from "@spellwake/application-contracts";
import type { ReadyMatch } from "../../match/match-sources";
import { useCardSearch, useDeckLabels } from "../../data/catalogue";
import { nameChoices, offeredNameChoices, type NameFilter } from "../../match/decision-display";
import { promptCardNameReady, promptCardNameReply } from "../../match/decision-drafts";
import { DecisionWorkspace, DecisionStage } from "./DecisionStage";
import { UNFILTERED_CHOICES } from "./choice-filter";
import { ColorChoices, type Domain, type Shared } from "./DecisionCard";
import * as s from "./match.css";
import * as p from "./prompt-choice.css";

const titles: Partial<Record<PlayerDecision["kind"], string>> = {
  "planeswalker-type": "Choose a planeswalker type",
  "attack-direction": "Choose an attack direction",
  "zone-replacement": "Choose how to proceed",
  "copy-targets": "Choose targets for the copy",
  "damage-order": "Choose damage order",
  "damage-source": "Choose a damage source",
  "mana-color": "Choose a color",
  "creature-type": "Choose a creature type",
  "optional-effect": "Use this effect?",
  modes: "Choose a mode",
  "card-name": "Choose a card name",
};

type RichChoiceOption = {
  handle: string;
  label: string;
  typeLine?: string | null | undefined;
  colors?: readonly ("W" | "U" | "B" | "R" | "G")[] | null | undefined;
};

function ChoiceResults({ options, choice, pending, select }: {
  options: readonly RichChoiceOption[];
  choice: string | null;
  pending: boolean;
  select: (handle: string) => void;
}) {
  return (
    <div className={p.results} role="listbox" aria-label="Matching choices">
      {options.map((opt) => {
        const picked = opt.handle === choice;
        return (
          <button
            type="button"
            role="option"
            aria-selected={picked}
            className={p.cardResultRow}
            key={opt.handle}
            disabled={pending}
            data-picked={picked ? "true" : undefined}
            onClick={() => select(opt.handle)}
          >
            <span className={p.cardResultText}>
              <span className={p.cardResultName}>{opt.label}</span>
              {opt.typeLine && (
                <span className={p.cardResultType}>{opt.typeLine}</span>
              )}
            </span>
            <span className={p.cardResultMeta}>
              {opt.colors && opt.colors.length > 0 && (
                <span className={p.cardResultPips} aria-hidden="true">
                  {opt.colors.map((c) => (
                    <img
                      key={c}
                      src={`/mana-symbols/${c}.svg`}
                      alt=""
                      className={p.cardResultPip}
                    />
                  ))}
                </span>
              )}
              {picked && <Check size={16} className={p.cardResultCheck} aria-hidden="true" />}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/** Free-name replies use strings, unlike the server's indexed entry choices.
 * The playable catalogue can suggest names but is not the full vocabulary. */
export function CardNamePrompt({
  title, face, nonlandOnly, creatureOnly, nameFilter, pending, onChoose,
}: Pick<Shared, "face" | "pending" | "onChoose"> & { title: string; nonlandOnly: boolean; creatureOnly: boolean; nameFilter: NameFilter }) {
  const [text, setText] = useState("");
  const [query, setQuery] = useState("");
  const [pickedName, setPickedName] = useState<string | null>(null);
  const [manual, setManual] = useState(false);
  const [limit, setLimit] = useState(40);
  const value = text.trim();
  useEffect(() => {
    const timer = window.setTimeout(() => setQuery(value), 180);
    return () => window.clearTimeout(timer);
  }, [value]);
  const allowed = nameFilter?.allowedNames;
  const search = useCardSearch(allowed ? "" : query);
  const exactSearch = useCardSearch(allowed ? "" : query, true);
  const cards = [
    ...(exactSearch.data?.pages[0]?.items ?? []),
    ...(search.data?.pages.flatMap((page) => page.items) ?? []),
  ];
  const restricted = nonlandOnly || creatureOnly || !!nameFilter;
  const types = useDeckLabels(restricted
    ? cards.map(({ id }) => ({ definitionId: id, printingId: null })) : []);
  const byId = new Map(types.data?.cards.map((card) => [card.id, card]));
  const metaByName = new Map<
    string,
    { typeLine?: string | null | undefined; colors?: readonly ("W" | "U" | "B" | "R" | "G")[] | null | undefined }
  >();
  for (const card of cards) {
    if (!metaByName.has(card.name)) {
      metaByName.set(card.name, {
        typeLine: card.typeLine ?? byId.get(card.id)?.typeLine,
        colors: card.colors,
      });
    }
  }
  const entries = allowed
    ? offeredNameChoices(allowed, value)
    : cards.flatMap((card) =>
        nameChoices(card.name, card.typeLine ?? byId.get(card.id)?.typeLine, nonlandOnly, creatureOnly,
          nameFilter, card.manaValue ?? byId.get(card.id)?.manaValue),
      );
  const matches = entries.filter(({ label }) => label.toLowerCase() === value.toLowerCase());
  const exact = matches.find((entry) => !entry.excluded) ?? matches[0];
  const busy = !allowed && !!value && (query !== value || search.isFetching || exactSearch.isFetching ||
    (restricted && !!cards.length && types.isFetching));
  const names = [...new Set(entries.filter((e) => !e.excluded).map((e) => e.label))];
  const chosen =
    pickedName && names.includes(pickedName)
      ? pickedName
      : busy || exact?.excluded
        ? null
        : exact?.label ?? (!allowed && manual ? value : null);
  const valid = !!chosen && promptCardNameReady(chosen);
  return (
    <DecisionWorkspace title={title} face={face} pending={pending} enabled={valid}
      onConfirm={() => { if (valid && chosen) onChoose(promptCardNameReply(chosen)); }}>
      <div className={p.searchPrompt}>
        <TextField label="Search card names" placeholder="Search card names…" type="search"
          treatment="compact-form" hideLabel value={text} maxLength={PLAYER_PROMPT_NAME_BYTES} disabled={pending}
          onValueChange={(v) => { setText(v); setPickedName(null); setManual(false); setLimit(40); }} />
        {!value && !allowed && (
          <p className={p.promptHint}>
            Type a card name to search the catalogue.
          </p>
        )}
        {busy ? (
          <div className={p.searchLoading} role="status" aria-label="Searching cards">
            <LoaderCircle size={20} className={p.searchSpinner} aria-hidden="true" />
          </div>
        ) : (value || allowed) && (
          <>
            {exact?.excluded && <p role="status" className={p.promptHint}>{nameFilter ? "That card does not match." : creatureOnly ? "Choose a creature card." : "Choose a nonland card."}</p>}
            {allowed && !names.length && <p role="status" className={p.promptHint}>No matching names.</p>}
            {!!names.length && <ChoiceResults
              options={(allowed ? names.slice(0, limit) : names).map((label) => {
                const meta = metaByName.get(label);
                return {
                  handle: label,
                  label,
                  typeLine: meta?.typeLine,
                  colors: meta?.colors,
                };
              })}
              choice={chosen}
              pending={pending}
              select={(name) => { setPickedName(name); setManual(false); }} />}
            {allowed && names.length > limit && <ActionButton disabled={pending}
              onClick={() => setLimit((count) => count + 40)}>More names</ActionButton>}
            {!allowed && search.hasNextPage && <ActionButton disabled={pending}
              onClick={() => void search.fetchNextPage()}>More names</ActionButton>}
            {!allowed && !exact && promptCardNameReady(value) && (
              <button
                type="button"
                className={p.unverifiedOption}
                disabled={pending}
                aria-pressed={manual && !pickedName}
                data-picked={manual && !pickedName ? "true" : undefined}
                onClick={() => {
                  setPickedName(null);
                  setManual((curr) => !curr);
                }}
              >
                <span>Use custom name “{value}”</span>
                <span className={p.unverifiedTag}>Unverified</span>
              </button>
            )}
          </>
        )}
      </div>
    </DecisionWorkspace>
  );
}

type Props = Omit<Shared, "subject"> & {
  decision: PlayerDecision;
  subjectFace?: string | undefined;
  subjectCardFace?: import("./DecisionStage").ChoiceFace | null | undefined;
  domain: Domain<"options">;
  search: ReadyMatch["searchChoices"];
};

export function DecisionOptions({
  decision,
  subjectFace,
  subjectCardFace,
  domain,
  search,
  pending,
  onChoose,
}: Props) {
  const [choice, setChoice] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [history, setHistory] = useState<string[]>([]);
  const [result, setResult] = useState<{
    key: string;
    page: PlayerChoicePage | null;
  }>();
  const filter = text.trim();
  const cursor = history.at(-1) ?? null;
  const { decision: id, basis, kind } = decision;
  const query = domain.query;
  const key = JSON.stringify([basis, id, query, filter, cursor]);
  const page = result?.key === key ? result.page : undefined;
  useEffect(() => {
    if (!query) return;
    const controller = new AbortController();
    const { signal } = controller;
    let delay = 1000;
    const load = async () => {
      const request = { basis, decision: id, query, cursor, limit: "8" };
      try {
        const response = await search?.(request, filter, signal);
        if (signal.aborted) return;
        setResult({ key, page: response ?? null });
        if (response) return;
      } catch {
        if (signal.aborted) return;
        setResult({ key, page: null });
      }
      if (search) timer = window.setTimeout(() => void load(), delay);
      delay = Math.min(delay * 2, 8000);
    };
    let timer = window.setTimeout(() => void load(), filter ? 180 : 0);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [query, basis, cursor, id, search, filter, key]);

  const local = domain.options.filter((o) =>
    o.label.toLowerCase().includes(filter.toLowerCase()),
  );
  const options = cursor ? [] : [...local];
  for (const option of page?.options ?? []) {
    if (!options.some((o) => o.handle === option.handle)) options.push(option);
  }
  const next = page?.nextCursor;
  const title = titles[kind] ?? "Choose one";
  const hideSyntheticManaSubject =
    kind === "mana-color" &&
    !subjectFace &&
    !subjectCardFace?.src &&
    Boolean(decision.subjectLabel) &&
    /^mana ability$/i.test(decision.subjectLabel!.trim());
  const face = hideSyntheticManaSubject
    ? null
    : (subjectCardFace ??
      (decision.subjectLabel ? { name: decision.subjectLabel, src: subjectFace } : null));
  const chosen = options.find((option) => option.handle === choice);
  const searchList = !!query || domain.options.length > UNFILTERED_CHOICES;
  const colors =
    !searchList &&
    options.length >= 2 &&
    options.length <= 6 &&
    options.every((o) =>
      /^(white|blue|black|red|green|colorless|colourless)$/i.test(o.label),
    );
  if (!searchList && !colors && options.length)
    return (
      <DecisionStage
        title={title}
        face={face}
        pending={pending}
        choices={options.map((o) => ({ id: o.handle, label: o.label }))}
        onChoose={(option) => onChoose({ kind: "option", option })}
      />
    );
  return (
    <DecisionWorkspace
      title={title}
      face={face}
      pending={pending}
      confirmLabel="Confirm"
      enabled={!!chosen}
      onConfirm={() => {
        if (chosen) onChoose({ kind: "option", option: chosen.handle });
      }}
    >
      <div className={searchList ? p.searchPrompt : undefined}>
        {searchList && (
          <TextField
            label={kind === "card-name" ? "Search card names" : "Search choices"}
            hideLabel
            placeholder={
              kind === "card-name" ? "Search card names" : "Search choices"
            }
            type="search"
            treatment="compact-form"
            value={text}
            maxLength={256}
            disabled={pending}
            onValueChange={(value) => {
              setChoice(null);
              setText(value);
              setHistory([]);
            }}
          />
        )}
        {colors ? (
          <ColorChoices
            options={options.map((o) => ({ id: o.handle, label: o.label }))}
            value={choice}
            onChange={setChoice}
            disabled={pending}
          />
        ) : (
          options.length > 0 && (
            <ChoiceResults options={options} choice={choice} pending={pending} select={setChoice} />
          )
        )}
        {query && page === null ? (
          <p role="status" className={p.promptHint}>Reconnecting to choices…</p>
        ) : query && !page ? (
          <div className={p.searchLoading} role="status" aria-label="Searching choices">
            <LoaderCircle size={20} className={p.searchSpinner} aria-hidden="true" />
          </div>
        ) : !options.length ? (
          <p role="status" className={p.promptHint}>
            No matches
          </p>
        ) : null}
        {(cursor || next) && (
          <div className={s.decisionRow}>
            <ActionButton
              disabled={pending || !cursor}
              onClick={() => {
                setChoice(null);
                setHistory(history.slice(0, -1));
              }}
            >
              Previous
            </ActionButton>
            <ActionButton
              disabled={pending || !next}
              onClick={() => {
                setChoice(null);
                if (next) setHistory([...history, next]);
              }}
            >
              Next
            </ActionButton>
          </div>
        )}
      </div>
    </DecisionWorkspace>
  );
}
