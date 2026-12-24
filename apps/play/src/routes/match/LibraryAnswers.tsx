import { useEffect, useState } from "react";
import { decisionManaCost } from "../../match/decision-mana";
import { CastPrice } from "./CastSteps";
import { orderedSearchChoices } from "../../match/decision-display";
import { ActionButton, TextField } from "@spellwake/ui";
import { DecisionStage, DecisionWorkspace } from "./DecisionStage";
import { usePhysicalDecisionHost } from "./PhysicalDecisionHost";
import { useDecisionHistory } from "./use-decision-history";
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
  searchGroupAllowed,
  libraryTopReply,
  moveLibraryTopCard,
  moved,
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
import * as ui from "./decision-fields.css";

function PhysicalPilePreviewCard({
  zoneId,
  zoneLabel,
  index,
  handle,
  name,
  src,
  rulesText,
  selected,
}: {
  zoneId: string;
  zoneLabel: string;
  index: number;
  handle: string;
  name: string;
  src?: string | null | undefined;
  rulesText?: string | undefined;
  selected: boolean;
}) {
  const host = usePhysicalDecisionHost();
  const key = `choose-pile:${zoneId}:${handle}`;
  const slot = host?.active ? host.layout?.slotsByKey.get(key) : undefined;
  useEffect(() => {
    if (!host?.active) return;
    return host.registerCard({
      zoneId,
      zoneLabel,
      index,
      card: {
        key,
        faceUrl: src ?? undefined,
        fallback: { name, rulesText },
        deck: host.defaultDeck,
        selected,
        rim: selected ? "gold" : null,
      },
    });
  }, [host, zoneId, zoneLabel, index, key, src, name, rulesText, selected]);
  return (
    <span
      className={ui.piece}
      data-print={Boolean(src)}
      data-physical-decision-card={host?.active ? key : undefined}
      data-physical-slot={slot ? "true" : undefined}
      style={
        slot
          ? {
              left: `${slot.stageCenterX - slot.stageWidth / 2}px`,
              top: `${slot.stageCenterY - slot.stageHeight / 2}px`,
              width: `${slot.stageWidth}px`,
              height: `${slot.stageHeight}px`,
              zIndex: slot.depthOrder,
              pointerEvents: "none",
              display: slot.visible ? undefined : "none",
            }
          : undefined
      }
    >
      <span className={host?.active ? ui.srOnlyName : undefined}>{name}</span>
    </span>
  );
}

function ChoosePileZoneButton({
  index,
  pile,
  selected,
  pending,
  cardFace,
  onSelect,
}: {
  index: number;
  pile: readonly string[];
  selected: boolean;
  pending: boolean;
  cardFace: NonNullable<Shared["cardFace"]>;
  onSelect: () => void;
}) {
  const host = usePhysicalDecisionHost();
  const zoneId = `pile-${index}`;
  const zoneLabel = index === 0 ? "Pile one" : "Pile two";
  useEffect(() => {
    if (!host?.active) return;
    return host.registerZone(zoneId, zoneLabel);
  }, [host, zoneId, zoneLabel]);
  const zoneRect = host?.hasPhysicalCards
    ? host.layout?.zonesById.get(zoneId)
    : undefined;
  return (
    <button
      type="button"
      data-choice={index + 1}
      data-physical-zone={zoneRect ? "true" : undefined}
      style={
        zoneRect
          ? {
              left: `${zoneRect.left}px`,
              top: `${zoneRect.top}px`,
              width: `${zoneRect.width}px`,
              height: `${zoneRect.height}px`,
            }
          : undefined
      }
      className={ui.zone}
      disabled={pending}
      aria-pressed={selected}
      onClick={onSelect}
    >
      <span className={ui.zoneTitle}>
        {zoneLabel} · {pile.length}
      </span>
      <span className={ui.cards}>
        {pile.length === 0 && <span className={l.direction}>No cards</span>}
        {pile.map((handle, cardIdx) => {
          const { name, src, rulesText } = cardFace(handle);
          return (
            <PhysicalPilePreviewCard
              key={handle}
              zoneId={zoneId}
              zoneLabel={zoneLabel}
              index={cardIdx}
              handle={handle}
              name={name}
              src={src}
              rulesText={rulesText}
              selected={selected}
            />
          );
        })}
      </span>
    </button>
  );
}

/** Both piles are indivisible choices. An empty pile is still a legal reply. */
export function ChoosePile({
  piles,
  cardFace,
  pending,
  onChoose,
}: {
  piles: NonNullable<Domain<"number">["piles"]>;
  cardFace: NonNullable<Shared["cardFace"]>;
} & Pick<Shared, "pending" | "onChoose">) {
  const [selected, select, undo] = useDecisionHistory<number | null>(() => null);
  return (
    <DecisionWorkspace
      wide
      title="Choose a pile"
      pending={pending}
      enabled={selected !== null}
      onUndo={undo}
      onConfirm={() => {
        if (selected !== null) onChoose({ kind: "number", value: String(selected + 1) });
      }}
    >
      {piles.map((pile, index) => (
        <ChoosePileZoneButton
          key={index}
          index={index}
          pile={pile}
          selected={selected === index}
          pending={pending}
          cardFace={cardFace}
          onSelect={() => select(() => index)}
        />
      ))}
    </DecisionWorkspace>
  );
}

export function LibraryTop({
  domain,
  kind,
  cardFace,
  pending,
  onChoose,
}: { domain: Domain<"library-top">; kind: PlayerDecision["kind"] } & Shared) {
  const [draft, setDraft, undo] = useDecisionHistory(() => initialLibraryTopDraft(domain));
  const surveil = kind === "surveil";
  const title = (surveil ? "Surveil " : "Scry ") + domain.inspected.length;
  const names = new Map(
    domain.inspected.map(({ handle, label }) => [handle, label]),
  );
  const only = domain.inspected[0];
  if (only && domain.inspected.length === 1) {
    const keep = draft.top.length === 1;
    return (
      <DecisionStage
        title={title}
        face={cardFace?.(only.handle, only.label) ?? { name: only.label }}
        pending={pending}
        choices={[
          { id: "top", label: "Keep on top" },
          { id: "other", label: surveil ? "Put in graveyard" : "Put on bottom" },
        ]}
        onUndo={undo}
        selected={[keep ? "top" : "other"]}
        onChoose={(id) => {
          if ((id === "top") !== keep)
            setDraft((curr) => moveLibraryTopCard(curr, keep ? "top" : "other", 0, "transfer"));
        }}
        next={{
          enabled: true,
          onActivate: () => onChoose(libraryTopReply(draft, surveil)),
        }}
      />
    );
  }
  function pile(key: keyof LibraryTopDraft, label: string, ordered: boolean) {
    const cards = draft[key];
    const sortable = ordered && cards.length > 1;
    const destination = key === "other" ? "top" : surveil ? "graveyard" : "bottom";
    return (
      <CardZone
        title={label + " · " + cards.length}
        zone={key}
        controls={sortable && <span className={l.direction}>Draw order · first to last</span>}
      >
        {cards.length
          ? cards.map((handle, i) => {
              const name = names.get(handle)!;
              const transfer = (to?: number) =>
                setDraft((curr) =>
                  moveLibraryTopCard(curr, key, i, "transfer", to),
                );
              return (
                <DecisionCardChoice
                  key={handle}
                  cardKey={handle}
                  orderPosition={i}
                  face={cardFace?.(handle, name) ?? { name }}
                  label={`${name} · ${label} · ${i + 1} of ${cards.length} · Move to ${destination}`}
                  disabled={pending}
                  selected={false}
                  index={sortable ? i : undefined}
                  onClick={() => transfer()}
                  move={{
                    transfer: (_, to) => transfer(to),
                    reorder:
                      sortable
                        ? (to) =>
                            setDraft((curr) =>
                              to === i || to < 0 || to >= curr[key].length
                                ? curr
                                : { ...curr, [key]: moved(curr[key], i, to) },
                            )
                        : undefined,
                  }}
                  hint={"Move to " + destination}
                />
              );
            })
          : <span className={l.direction}>Drop cards here</span>}
      </CardZone>
    );
  }
  return (
    <DecisionWorkspace
      wide
      title={title}
      pending={pending}
      enabled
      onUndo={undo}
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
      // The batch describes the choice, not where its cards ultimately go.
      return domain.restriction
        ? `Find ${quantity} with different ${domain.restriction.kind === "different-names" ? "names" : "powers"}`
        : `Find ${quantity}`;
    case "exile-batch":
      return `Exile ${quantity} from the library`;
    default:
      return `Search the library for ${quantity}`;
  }
}

export type SearchCast = NonNullable<Search["castOffers"]>[number];

export function LibrarySearch({
  onCast,
  domain,
  nameOf,
  cardFace,
  pending,
  onChoose,
}: { domain: Search; onCast?: ((offer: SearchCast) => void) | undefined } & Names & Shared) {
  const [draft, setDraft, undo] = useDecisionHistory<LibrarySearchDraft>(() =>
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
      (selected.size < max && searchGroupAllowed(domain, [...draft.selected, handle])) ||
      (max === 1 && domain.mode !== "divide-pile"));
  // Each choice is a separate command. A cast neither selects a search result
  // nor consumes the pending search decision.
  const [casting, setCasting] = useState(false);
  const [chosen, setChosen, undoCast, resetCast] = useDecisionHistory<string | null>(() => null);
  const castOffers = domain.castOffers ?? [];
  const selectedCast = castOffers.find(offer => offer.source === chosen);
  const casts = onCast && castOffers.length > 0 && (
    <ActionButton disabled={pending} onClick={() => setCasting(true)}>Cast from library</ActionButton>
  );
  if (casting && onCast && castOffers.length) {
    const price = selectedCast?.payment?.spend.map(({ color, amount }) =>
      decisionManaCost(color, Number(amount))).join("");
    return (
      <DecisionWorkspace wide title="Cast from library" pending={pending}
        enabled={!!selectedCast} confirmLabel={selectedCast?.payment === null ? "Next" : "Cast"}
        onUndo={undoCast} onBack={() => { resetCast(null); setCasting(false); }}
        onConfirm={() => { if (selectedCast && !pending) onCast(selectedCast); }}>
        <CardZone title={selectedCast?.payment ? <CastPrice cost={price || "{0}"} /> : null}>
          {castOffers.map((offer, idx) => (
            <DecisionCardChoice key={offer.source} cardKey={offer.source} orderPosition={idx}
              face={cardFace?.(offer.source, offer.label) ?? { name: offer.label }}
              selected={chosen === offer.source} disabled={pending}
              onClick={() => setChosen(current => current === offer.source ? null : offer.source)}
            />
          ))}
        </CardZone>
      </DecisionWorkspace>
    );
  }
  const entry = domain.eligible[0];
  if (!entry)
    return (
      <DecisionWorkspace
        title={casts ? "Search library" : "Search complete"}
        pending={pending}
        enabled={ready}
        onUndo={undo}
        onConfirm={confirm}
      >
        {casts}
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
          zone={first ? "one" : "two"}
          title={
            (first ? "Pile one" : "Pile two") +
            " · " +
            cards.length +
            (first && max < domain.eligible.length ? " / " + max : "")
          }
        >
          {cards.length
            ? cards.map((opt, idx) => (
                <DecisionCardChoice
                  key={opt.handle}
                  cardKey={opt.handle}
                  orderPosition={idx}
                  face={display(opt)}
                  selected={false}
                  disabled={!enabled(opt.handle)}
                  move={{ transfer: () => toggle(opt.handle) }}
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
        onUndo={undo}
        onConfirm={confirm}
      >
        {casts}
        {(["hand", "graveyard"] as const).slice(0, both ? 2 : 1).map((slot) => (
          <CardZone key={slot} zone={slot} title={slot === "hand" ? "Hand" : "Graveyard"}>
            {domain.eligible.map((opt, idx) => (
              <DecisionCardChoice
                key={opt.handle}
                cardKey={`${slot}:${opt.handle}`}
                orderPosition={idx}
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
  const available = orderedSearchChoices(
    domain.eligible, split || timestamp ? draft.selected : [], filter,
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
  const instructions = domain.restriction && domain.mode !== "hand-batch"
    ? domain.restriction.kind === "different-names" ? "Different names" : "Different powers"
    : split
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
      onUndo={undo}
      confirmLabel={max > 1 && selected.size ? `Confirm (${selected.size})` : "Confirm"}
      onConfirm={confirm}
    >
      <CardZone
        title={casts ? <div className={ui.controls}>{heading}{casts}</div> : heading}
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
            {!(split || timestamp) && (filter || domain.restriction) && draft.selected.length > 0 && (
              <span>Selected · {draft.selected.map(name).join(", ")}</span>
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
          ? available.map((opt, idx) => (
              <DecisionCardChoice
                key={opt.handle}
                cardKey={opt.handle}
                orderPosition={idx}
                selected={selected.has(opt.handle)}
                face={display(opt)}
                disabled={!enabled(opt.handle)}
                move={
                  (split || timestamp) &&
                  selected.has(opt.handle) &&
                  draft.selected.length > 1
                    ? {
                        reorder: (to) =>
                          setDraft((curr) => ({
                            ...curr,
                            selected: moved(
                              curr.selected,
                              curr.selected.indexOf(opt.handle),
                              to,
                            ),
                          })),
                      }
                    : undefined
                }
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
