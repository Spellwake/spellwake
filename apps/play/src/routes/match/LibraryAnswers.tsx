import { useState } from "react";
import { ActionButton, TextField } from "@spellwake/ui";
import { ChevronLeft, ChevronRight } from "@spellwake/ui/icons";
import { DecisionStage, DecisionWorkspace } from "./DecisionStage";
import type { PlayerDecision } from "@spellwake/application-contracts";
import {
  initialLibrarySearchDraft,
  initialLibraryTopDraft,
  librarySearchEntering,
  librarySearchMax,
  librarySearchReady,
  librarySearchReply,
  librarySearchSetHandGraveyard,
  librarySearchToggle,
  libraryTopReply,
  moveLibraryTopCard,
  type LibrarySearchDraft,
  type LibraryTopDraft,
} from "../../match/decision-drafts";
import {
  ColorChoices,
  CardZone,
  DecisionCardChoice,
  type Domain,
  type Names,
  type Shared,
} from "./DecisionCard";

import * as p from "./prompt-choice.css";
import * as l from "./library-answers.css";

export function LibraryTop({
  domain,
  kind,
  cardFace,
  pending,
  onChoose,
}: { domain: Domain<"library-top">; kind: PlayerDecision["kind"] } & Shared) {
  const [draft, setDraft] = useState(() => initialLibraryTopDraft(domain));
  const surveil = kind === "surveil";
  const title = (surveil ? "Surveil " : "Scry ") + domain.inspected.length;
  const names = new Map(
    domain.inspected.map(({ handle, label }) => [handle, label]),
  );
  function pile(key: keyof LibraryTopDraft, label: string, ordered: boolean) {
    const cards = draft[key];
    const move = (index: number, operation: "earlier" | "later" | "transfer") =>
      setDraft((curr) => moveLibraryTopCard(curr, key, index, operation));
    return (
      <CardZone
        title={label + " · " + cards.length}
        controls={
          ordered && cards.length === 2 ? (
            <ActionButton disabled={pending} onClick={() => move(0, "later")}>
              Swap order
            </ActionButton>
          ) : undefined
        }
      >
        {cards.length
          ? cards.map((handle, i) => {
              const name = names.get(handle)!;
              return (
                <div
                  key={handle}
                  className={l.slot}
                  data-dense={cards.length > 2}
                >
                  <DecisionCardChoice
                    face={cardFace?.(handle, name) ?? { name }}
                    label={name + " (" + label + ")"}
                    disabled={pending}
                    selected={false}
                    index={ordered && cards.length > 1 ? i : undefined}
                    onClick={() => move(i, "transfer")}
                    hint={
                      "Move to " +
                      (key === "other"
                        ? "top"
                        : surveil
                          ? "graveyard"
                          : "bottom")
                    }
                  />
                  {ordered && cards.length > 2 && (
                    <div className={l.moves}>
                      <ActionButton
                        treatment="compact-form"
                        aria-label={"Move " + name + " earlier"}
                        icon={<ChevronLeft />}
                        disabled={pending || !i}
                        onClick={() => move(i, "earlier")}
                      />
                      <ActionButton
                        treatment="compact-form"
                        aria-label={"Move " + name + " later"}
                        icon={<ChevronRight />}
                        disabled={pending || i === cards.length - 1}
                        onClick={() => move(i, "later")}
                      />
                    </div>
                  )}
                </div>
              );
            })
          : "No cards"}
      </CardZone>
    );
  }
  return (
    <DecisionWorkspace
      wide
      title={title}
      pending={pending}
      enabled
      onConfirm={() => onChoose(libraryTopReply(draft, surveil))}
    >
      {pile("top", "Top of library", true)}
      {pile("other", surveil ? "Graveyard" : "Bottom of library", !surveil)}
    </DecisionWorkspace>
  );
}
type Search = Domain<"library-search">;

function searchTitle(domain: Search, max: number) {
  const count = max === 1 ? "1 card" : `${max} cards`;
  const quantity = domain.required
    ? max === 1
      ? count
      : `1 to ${count}`
    : `up to ${count}`;
  switch (domain.mode) {
    case "look-top":
      return domain.inspected.length === 1
        ? "Look at the top card"
        : `Look at the top ${domain.inspected.length} cards`;
    case "explore":
      return "Explore";
    case "divide-pile":
      return "Divide into two piles";
    case "battlefield-then-hand":
      return "Battlefield, then hand";
    case "battlefield-timestamp-order":
      return "Enter the battlefield together";
    case "hand-batch":
      return `Find ${quantity} for your hand`;
    case "exile-batch":
      return `Exile ${quantity} from the library`;
    default:
      return `Search the library for ${quantity}`;
  }
}

export function LibrarySearch({
  domain,
  nameOf,
  cardFace,
  pending,
  onChoose,
}: { domain: Search } & Names & Shared) {
  const [draft, setDraft] = useState<LibrarySearchDraft>(() =>
    initialLibrarySearchDraft(domain),
  );
  const [filter, setFilter] = useState("");
  const title = searchTitle(domain, librarySearchMax(domain));
  const max = librarySearchMax(domain);
  const ready = librarySearchReady(domain, draft);
  const confirm = () => onChoose(librarySearchReply(domain, draft));
  const selected = new Set(draft.selected);
  const toggle = (handle: string) =>
    setDraft((curr) => librarySearchToggle(domain, curr, handle));
  const display = ({ handle, label }: Search["eligible"][number]) =>
    cardFace?.(handle, label) ?? { name: label };
  const enabled = (handle: string) =>
    !pending &&
    (selected.has(handle) ||
      selected.size < max ||
      (max === 1 && domain.mode !== "divide-pile"));
  const entry = domain.eligible[0];
  if (!entry)
    return (
      <DecisionWorkspace
        title="Search complete"
        pending={pending}
        enabled={ready}
        onConfirm={confirm}
      >
        <div className={l.empty} role="status">
          <strong>No eligible cards</strong>
          {domain.inspected.length > 0 && (
            <p className={p.promptHint}>
              Inspected · {domain.inspected.join(", ")}
            </p>
          )}
        </div>
      </DecisionWorkspace>
    );
  if (domain.mode === "explore" && domain.eligible.length === 1) {
    const graveyard = librarySearchToggle(domain, draft, entry.handle);
    return (
      <DecisionStage
        title="Explore"
        face={display(entry)}
        pending={pending}
        choices={[
          { id: "top", label: "Leave on top", disabled: !ready },
          {
            id: "graveyard",
            label: "Put into graveyard",
            disabled: !max || !librarySearchReady(domain, graveyard),
          },
        ]}
        onChoose={(id) =>
          onChoose(librarySearchReply(domain, id === "top" ? draft : graveyard))
        }
      />
    );
  }
  if (domain.mode === "divide-pile") {
    const pile = (first: boolean) => {
      const cards = domain.eligible.filter(
        (opt) => selected.has(opt.handle) === first,
      );
      return (
        <CardZone
          title={
            (first ? "Pile one" : "Pile two") +
            " · " +
            cards.length +
            (first && max < domain.eligible.length
              ? " (up to " + max + ")"
              : "")
          }
        >
          {cards.length
            ? cards.map((opt) => (
                <DecisionCardChoice
                  key={opt.handle}
                  face={display(opt)}
                  selected={false}
                  disabled={!enabled(opt.handle)}
                  hint={first ? "Move to pile two" : "Move to pile one"}
                  onClick={() => toggle(opt.handle)}
                />
              ))
            : "No cards"}
        </CardZone>
      );
    };
    return (
      <DecisionWorkspace
        wide
        title={title}
        enabled={ready}
        pending={pending}
        onConfirm={confirm}
      >
        {pile(true)}
        {pile(false)}
      </DecisionWorkspace>
    );
  }
  if (domain.mode === "hand-graveyard") {
    const both = domain.eligible.length > 1;
    return (
      <DecisionWorkspace
        title={
          both
            ? "Choose a card for hand and one for graveyard"
            : "Choose a card for hand"
        }
        wide
        pending={pending}
        enabled={ready}
        onConfirm={confirm}
      >
        {(["hand", "graveyard"] as const).slice(0, both ? 2 : 1).map((slot) => (
          <CardZone key={slot} title={slot === "hand" ? "Hand" : "Graveyard"}>
            {domain.eligible.map((opt) => (
              <DecisionCardChoice
                key={opt.handle}
                face={display(opt)}
                disabled={pending}
                selected={draft[slot] === opt.handle}
                onClick={() =>
                  setDraft((curr) =>
                    librarySearchSetHandGraveyard(
                      domain,
                      curr,
                      slot,
                      opt.handle,
                    ),
                  )
                }
              />
            ))}
          </CardZone>
        ))}
      </DecisionWorkspace>
    );
  }
  const split = domain.mode === "battlefield-then-hand";
  const timestamp = domain.mode === "battlefield-timestamp-order";
  const entering = librarySearchEntering(domain, draft);
  const offers = (domain.entryColorOffers ?? []).filter((o) =>
    entering.includes(o.object),
  );
  const reveals = (domain.entryRevealOffers ?? []).filter((o) =>
    entering.includes(o.object),
  );
  const available = domain.eligible.filter((o) =>
    o.label.toLowerCase().includes(filter.trim().toLowerCase()),
  );
  const name = (handle: string) =>
    domain.eligible.find((o) => o.handle === handle)?.label ?? nameOf(handle);
  const remaining = domain.eligible.map((o) => o.label);
  const others =
    domain.mode === "look-top"
      ? domain.inspected.filter((label) => {
          const i = remaining.indexOf(label);
          if (i < 0) return true;
          remaining.splice(i, 1);
          return false;
        })
      : [];
  const instructions = split
    ? "First to battlefield, second to hand"
    : timestamp
      ? "Choose in timestamp order"
      : domain.mode === "battlefield-or-hand"
        ? "Choose a card and destination"
        : domain.mode === "explore"
          ? "Choose a card for graveyard or leave on top"
          : domain.mode === "look-top"
            ? domain.required
              ? "Choose one card"
              : "Choose up to one card"
            : domain.sharedLandType
              ? "Two lands must share a land type"
              : domain.forestAndPlains
                ? "Up to one Forest and one Plains"
                : null;
  const heading =
    domain.eligible.length > 5 ? (
      <TextField
        label="Search library"
        hideLabel
        placeholder="Search library"
        type="search"
        value={filter}
        disabled={pending}
        onValueChange={setFilter}
      />
    ) : (
      instructions
    );
  return (
    <DecisionWorkspace
      wide
      title={title}
      pending={pending}
      enabled={ready}
      onConfirm={confirm}
    >
      <CardZone
        title={heading}
        controls={
          <>
            {domain.eligible.length > 5 && instructions && (
              <span>{instructions}</span>
            )}
            {others.length > 0 && (
              <span className={p.promptHint}>
                Ineligible · {others.join(", ")}
              </span>
            )}
            {filter && draft.selected.length > 0 && (
              <span>Selected · {draft.selected.map(name).join(", ")}</span>
            )}
            {(split || timestamp) && draft.selected.length === 2 && (
              <ActionButton
                disabled={pending}
                onClick={() =>
                  setDraft((curr) => ({
                    ...curr,
                    selected: [...curr.selected].reverse(),
                  }))
                }
              >
                Swap order
              </ActionButton>
            )}
            {domain.mode === "battlefield-or-hand" &&
              draft.selected.length > 0 &&
              [true, false].map((battlefield) => (
                <ActionButton
                  key={String(battlefield)}
                  aria-pressed={draft.battlefield === battlefield}
                  disabled={pending}
                  onClick={() => setDraft((curr) => ({ ...curr, battlefield }))}
                >
                  {battlefield ? "Battlefield" : "Hand"}
                </ActionButton>
              ))}
          </>
        }
      >
        {available.length
          ? available.map((opt) => (
              <DecisionCardChoice
                key={opt.handle}
                selected={selected.has(opt.handle)}
                face={display(opt)}
                disabled={!enabled(opt.handle)}
                index={
                  (split || timestamp) && selected.has(opt.handle)
                    ? draft.selected.indexOf(opt.handle)
                    : undefined
                }
                onClick={() => toggle(opt.handle)}
              />
            ))
          : "No matches"}
      </CardZone>
      {(offers.length > 0 || reveals.length > 0) && (
        <div className={l.entries}>
          {offers.map((offer) => (
            <div key={offer.object} className={l.entry}>
              Entry color for {name(offer.object)}
              <ColorChoices
                options={offer.colors.map((color) => ({
                  id: color,
                  label: color,
                }))}
                value={draft.colors[offer.object]}
                disabled={pending}
                onChange={(id) => {
                  const color = offer.colors.find((c) => c === id);
                  if (color)
                    setDraft((curr) => ({
                      ...curr,
                      colors: { ...curr.colors, [offer.object]: color },
                    }));
                }}
              />
            </div>
          ))}
          {reveals.map((offer) => (
            <div key={offer.object} className={l.entry}>
              Reveal for {name(offer.object)}
              {[null, ...offer.cards].map((handle) => (
                <ActionButton
                  key={handle ?? "none"}
                  disabled={pending}
                  aria-pressed={
                    (draft.reveals[offer.object] ?? null) === handle
                  }
                  onClick={() =>
                    setDraft((curr) => ({
                      ...curr,
                      reveals: { ...curr.reveals, [offer.object]: handle },
                    }))
                  }
                >
                  {handle ? nameOf(handle) : "Don’t reveal"}
                </ActionButton>
              ))}
            </div>
          ))}
        </div>
      )}
    </DecisionWorkspace>
  );
}
