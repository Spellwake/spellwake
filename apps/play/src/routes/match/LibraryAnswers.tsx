import { useState, type ReactElement } from "react";
import { ActionButton } from "@spellwake/ui";
import { ArrowDown, ArrowUp, Check } from "@spellwake/ui/icons";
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
  moved,
  moveLibraryTopCard,
  type LibrarySearchDraft,
  type LibraryTopDraft,
} from "../../match/decision-drafts";
import {
  Card,
  manaName,
  range,
  type Domain,
  type Names,
  type Shared,
} from "./DecisionCard";
import * as s from "./match.css";
import * as p from "./prompt-choice.css";
import * as l from "./library-answers.css";

function MoveButtons({
  name,
  index,
  count,
  pending,
  move,
}: {
  name: string;
  index: number;
  count: number;
  pending: boolean;
  move: (direction: "earlier" | "later") => void;
}) {
  return (
    <span className={s.decisionControls}>
      <ActionButton
        aria-label={`Move ${name} earlier`}
        treatment="compact-form"
        icon={<ArrowUp />}
        className={l.arrow}
        disabled={pending || index === 0}
        onClick={() => move("earlier")}
      />
      <ActionButton
        aria-label={`Move ${name} later`}
        treatment="compact-form"
        icon={<ArrowDown />}
        className={l.arrow}
        disabled={pending || index === count - 1}
        onClick={() => move("later")}
      />
    </span>
  );
}

export function LibraryTop({
  domain,
  kind,
  subject,
  pending,
  onChoose,
}: {
  domain: Domain<"library-top">;
  kind: PlayerDecision["kind"];
} & Shared): ReactElement {
  const [draft, setDraft] = useState(() => initialLibraryTopDraft(domain));
  const surveil = kind === "surveil";
  const verb = surveil ? "Surveil" : "Scry";
  const title = `${verb} ${domain.inspected.length}`;
  const names = new Map(
    domain.inspected.map(({ handle, label }) => [handle, label]),
  );
  const pile = (
    key: keyof LibraryTopDraft,
    label: string,
    ordered: boolean,
  ) => (
    <div className={s.decisionList} role="group" aria-label={label}>
      <span className={p.promptHint}>
        {label}
        {draft[key].length === 0
          ? " · Empty"
          : ordered && draft[key].length > 1
            ? " · Draw order"
            : ""}
      </span>
      {draft[key].map((handle, index) => {
        const name = names.get(handle)!;
        const update = (move: "earlier" | "later" | "transfer") =>
          setDraft((curr) => moveLibraryTopCard(curr, key, index, move));
        return (
          <div key={handle} className={l.orderedRow}>
            <ActionButton
              className={l.option}
              treatment="compact-form"
              aria-label={`${name} (${label})`}
              title={`Move to ${key === "other" ? "top" : surveil ? "graveyard" : "bottom"}`}
              disabled={pending}
              onClick={() => update("transfer")}
            >
              {name}
            </ActionButton>
            {ordered && draft[key].length > 1 && (
              <MoveButtons
                name={name}
                index={index}
                count={draft[key].length}
                pending={pending}
                move={update}
              />
            )}
          </div>
        );
      })}
    </div>
  );
  return (
    <Card label={title} title={title} subject={subject}>
      {pile("top", "Top", true)}
      {pile("other", surveil ? "Graveyard" : "Bottom", !surveil)}
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending}
          onClick={() => onChoose(libraryTopReply(draft, surveil))}
        >
          Confirm {verb.toLowerCase()}
        </ActionButton>
      </div>
    </Card>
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

function searchAction(mode: Search["mode"], count: number) {
  switch (mode) {
    case "look-top":
      return count ? "Choose card" : "Skip";
    case "explore":
      return count ? "Put into graveyard" : "Leave on top";
    case "divide-pile":
      return "Confirm piles";
  }
  if (!count) return "Fail to find";
  switch (mode) {
    case "hand-batch":
      return `Put into hand (${count})`;
    case "exile-batch":
      return `Exile (${count})`;
    case "battlefield-timestamp-order":
      return count > 1 ? "Confirm order" : "Put onto battlefield";
    case "battlefield-then-hand":
      return count > 1 ? "Confirm destinations" : "Put onto battlefield";
    default:
      return "Confirm search";
  }
}

export function LibrarySearch({
  domain,
  nameOf,
  subject,
  pending,
  onChoose,
}: { domain: Domain<"library-search"> } & Names & Shared): ReactElement {
  const [draft, setDraft] = useState<LibrarySearchDraft>(() =>
    initialLibrarySearchDraft(domain),
  );
  const ready = librarySearchReady(domain, draft);
  const max = librarySearchMax(domain);

  const explored = domain.eligible[0];
  if (domain.mode === "explore" && explored && domain.eligible.length === 1) {
    const graveyard = librarySearchToggle(domain, draft, explored.handle);
    return (
      <Card label="Explore" title="Explore" subject={subject}>
        <span className={p.promptCopy}>{explored.label}</span>
        <div className={s.decisionRow}>
          <ActionButton
            disabled={pending || !ready}
            onClick={() => onChoose(librarySearchReply(domain, draft))}
          >
            Leave on top
          </ActionButton>
          <ActionButton
            disabled={pending || !max || !librarySearchReady(domain, graveyard)}
            onClick={() => onChoose(librarySearchReply(domain, graveyard))}
          >
            Put into graveyard
          </ActionButton>
        </div>
      </Card>
    );
  }

  if (domain.mode === "hand-graveyard") {
    const needsGraveyard = domain.eligible.length >= 2;
    return (
      <Card
        label="Library search"
        title={
          needsGraveyard
            ? "Choose 1 card for hand and 1 for graveyard"
            : "Choose a card for hand"
        }
        subject={subject}
      >
        <div className={s.decisionList}>
          {domain.eligible.map((opt) => {
            const inHand = draft.hand === opt.handle;
            const inGraveyard = draft.graveyard === opt.handle;
            return (
              <div key={opt.handle} className={s.decisionRow}>
                <span className={s.decisionLabel}>{opt.label}</span>
                <span className={s.decisionControls}>
                  <ActionButton
                    treatment="compact-form"
                    aria-pressed={inHand}
                    {...(inHand ? { icon: <Check /> } : {})}
                    disabled={pending}
                    onClick={() =>
                      setDraft((curr) =>
                        librarySearchSetHandGraveyard(
                          domain,
                          curr,
                          "hand",
                          opt.handle,
                        ),
                      )
                    }
                  >
                    Hand
                  </ActionButton>
                  {needsGraveyard && (
                    <ActionButton
                      treatment="compact-form"
                      aria-pressed={inGraveyard}
                      {...(inGraveyard ? { icon: <Check /> } : {})}
                      disabled={pending}
                      onClick={() =>
                        setDraft((curr) =>
                          librarySearchSetHandGraveyard(
                            domain,
                            curr,
                            "graveyard",
                            opt.handle,
                          ),
                        )
                      }
                    >
                      Graveyard
                    </ActionButton>
                  )}
                </span>
              </div>
            );
          })}
        </div>
        <div className={s.decisionRow}>
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() => onChoose(librarySearchReply(domain, draft))}
          >
            Confirm
          </ActionButton>
        </div>
      </Card>
    );
  }

  if (domain.mode === "battlefield-or-hand") {
    const chosen = draft.selected[0] ?? null;
    return (
      <Card
        label="Library search"
        title="Choose a card and destination"
        subject={subject}
      >
        <div className={s.decisionRow}>
          {domain.eligible.map((opt) => {
            const active = chosen === opt.handle;
            return (
              <ActionButton
                key={opt.handle}
                aria-pressed={active}
                {...(active ? { icon: <Check /> } : {})}
                disabled={pending}
                onClick={() =>
                  setDraft((curr) =>
                    librarySearchToggle(domain, curr, opt.handle),
                  )
                }
              >
                {opt.label}
              </ActionButton>
            );
          })}
        </div>
        {chosen !== null && (
          <div className={s.decisionRow}>
            <ActionButton
              treatment="compact-form"
              aria-pressed={draft.battlefield}
              {...(draft.battlefield ? { icon: <Check /> } : {})}
              disabled={pending}
              onClick={() =>
                setDraft((curr) => ({ ...curr, battlefield: true }))
              }
            >
              Put onto battlefield
            </ActionButton>
            <ActionButton
              treatment="compact-form"
              aria-pressed={!draft.battlefield}
              {...(!draft.battlefield ? { icon: <Check /> } : {})}
              disabled={pending}
              onClick={() =>
                setDraft((curr) => ({ ...curr, battlefield: false }))
              }
            >
              Put into hand
            </ActionButton>
          </div>
        )}
        <div className={s.decisionRow}>
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() => onChoose(librarySearchReply(domain, draft))}
          >
            {chosen === null
              ? "Fail to find"
              : draft.battlefield
                ? "Put onto battlefield"
                : "Put into hand"}
          </ActionButton>
        </div>
      </Card>
    );
  }

  const entering = librarySearchEntering(domain, draft);
  const colorOffers = (domain.entryColorOffers ?? []).filter((offer) =>
    entering.includes(offer.object),
  );
  const revealOffers = (domain.entryRevealOffers ?? []).filter((offer) =>
    entering.includes(offer.object),
  );
  const title = searchTitle(domain, max);
  const split = domain.mode === "battlefield-then-hand";
  const timestamp = domain.mode === "battlefield-timestamp-order";
  const divide = domain.mode === "divide-pile";
  const selected = new Set(draft.selected);
  const toggle = (handle: string) =>
    setDraft((curr) => librarySearchToggle(domain, curr, handle));
  const labels = new Map(
    domain.eligible.map(({ handle, label }) => [handle, label]),
  );

  // Only eligible cards have opaque handles. Keep the rest of a look visible
  // without accidentally making them selectable, including duplicate names.
  const otherInspected = () => {
    const remaining = [...labels.values()];
    return domain.inspected.filter((label) => {
      const i = remaining.indexOf(label);
      if (i === -1) return true;
      remaining.splice(i, 1);
      return false;
    });
  };
  const others = domain.mode === "look-top" ? otherInspected() : [];

  const pile = (first: boolean) => {
    const options = domain.eligible.filter(
      ({ handle }) => selected.has(handle) === first,
    );
    const label = first ? "Pile 1" : "Pile 2";
    return (
      <div className={s.decisionList} role="group" aria-label={label}>
        <span className={p.promptHint}>
          {label} · {options.length || "Empty"}
          {first && max < domain.eligible.length ? ` (up to ${max})` : ""}
        </span>
        <div className={s.decisionRow}>
          {options.map((option) => (
            <ActionButton
              key={option.handle}
              className={l.option}
              treatment="compact-form"
              title={`Move to pile ${first ? 2 : 1}`}
              disabled={pending || (!first && selected.size >= max)}
              onClick={() => toggle(option.handle)}
            >
              {option.label}
            </ActionButton>
          ))}
        </div>
      </div>
    );
  };

  return (
    <Card label="Library search" title={title} subject={subject}>
      {domain.mode === "look-top" && (
        <span className={p.promptHint}>
          {domain.required ? "Choose one card" : "Choose up to one card"}
        </span>
      )}
      {domain.mode === "explore" && (
        <span className={p.promptHint}>
          Choose a card to put into your graveyard or leave it on top.
        </span>
      )}
      {split && (
        <span className={p.promptHint}>
          The first enters tapped. The second goes to your hand.
        </span>
      )}
      {timestamp && (
        <span className={p.promptHint}>
          Choose {range(domain.required ? 1 : 0, max)} in timestamp order,
          earliest first.
        </span>
      )}
      {domain.sharedLandType && (
        <span className={p.promptHint}>Two lands must share a land type.</span>
      )}
      {domain.forestAndPlains && (
        <span className={p.promptHint}>
          Choose up to one Forest and one Plains.
        </span>
      )}
      {others.length > 0 && (
        <span className={p.promptHint}>Ineligible · {others.join(", ")}</span>
      )}
      {!domain.eligible.length ? (
        <span className={p.promptHint}>No eligible cards</span>
      ) : divide ? (
        <>
          {pile(true)}
          {pile(false)}
        </>
      ) : (
        <div className={s.decisionRow}>
          {domain.eligible.map((opt) => {
            const active = selected.has(opt.handle);
            return (
              <ActionButton
                key={opt.handle}
                treatment="compact-form"
                className={l.option}
                aria-pressed={active}
                {...(active ? { icon: <Check /> } : {})}
                disabled={
                  pending || (!active && max !== 1 && selected.size >= max)
                }
                onClick={() => toggle(opt.handle)}
              >
                {opt.label}
              </ActionButton>
            );
          })}
        </div>
      )}
      {(split || timestamp) &&
        draft.selected.map((handle, index) => {
          const label = labels.get(handle)!;
          return (
            <div key={handle} className={l.orderedRow}>
              <span className={s.decisionLabel}>
                {split ? (index === 0 ? "Battlefield" : "Hand") : index + 1} ·{" "}
                {label}
              </span>
              {draft.selected.length > 1 && (
                <MoveButtons
                  name={label}
                  index={index}
                  count={draft.selected.length}
                  pending={pending}
                  move={(direction) =>
                    setDraft((curr) => ({
                      ...curr,
                      selected: moved(
                        curr.selected,
                        index,
                        index + (direction === "earlier" ? -1 : 1),
                      ),
                    }))
                  }
                />
              )}
            </div>
          );
        })}
      {colorOffers.map((offer) => {
        const current = draft.colors[offer.object];
        const cardLabel =
          domain.eligible.find((o) => o.handle === offer.object)?.label ??
          nameOf(offer.object);
        return (
          <div key={`color-${offer.object}`} className={p.subGroup}>
            <span className={p.promptHint}>Entry color for {cardLabel}</span>
            <div className={s.decisionRow}>
              {offer.colors.map((color) => {
                const active = current === color;
                return (
                  <ActionButton
                    key={color}
                    treatment="compact-form"
                    aria-pressed={active}
                    {...(active ? { icon: <Check /> } : {})}
                    disabled={pending}
                    onClick={() =>
                      setDraft((curr) => ({
                        ...curr,
                        colors: { ...curr.colors, [offer.object]: color },
                      }))
                    }
                  >
                    {manaName(color)}
                  </ActionButton>
                );
              })}
            </div>
          </div>
        );
      })}
      {revealOffers.map((offer) => {
        const current = draft.reveals[offer.object] ?? null;
        const cardLabel =
          domain.eligible.find((o) => o.handle === offer.object)?.label ??
          nameOf(offer.object);
        return (
          <div key={`reveal-${offer.object}`} className={p.subGroup}>
            <span className={p.promptHint}>Reveal for {cardLabel}</span>
            <div className={s.decisionRow}>
              <ActionButton
                treatment="compact-form"
                aria-pressed={current === null}
                {...(current === null ? { icon: <Check /> } : {})}
                disabled={pending}
                onClick={() =>
                  setDraft((curr) => ({
                    ...curr,
                    reveals: { ...curr.reveals, [offer.object]: null },
                  }))
                }
              >
                Don’t reveal
              </ActionButton>
              {offer.cards.map((cardHandle) => {
                const active = current === cardHandle;
                return (
                  <ActionButton
                    key={cardHandle}
                    treatment="compact-form"
                    aria-pressed={active}
                    {...(active ? { icon: <Check /> } : {})}
                    disabled={pending}
                    onClick={() =>
                      setDraft((curr) => ({
                        ...curr,
                        reveals: {
                          ...curr.reveals,
                          [offer.object]: cardHandle,
                        },
                      }))
                    }
                  >
                    {nameOf(cardHandle)}
                  </ActionButton>
                );
              })}
            </div>
          </div>
        );
      })}
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !ready}
          onClick={() => onChoose(librarySearchReply(domain, draft))}
        >
          {domain.required && !draft.selected.length
            ? "Choose a card"
            : searchAction(domain.mode, draft.selected.length)}
        </ActionButton>
      </div>
    </Card>
  );
}
